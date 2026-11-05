import { cleanup, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ChatHarnessContext } from '@/hooks/useChatHarness';
import type { HarnessId } from '@/shared';
import { MoreMenu } from '@/pages/ChatPage/SessionHeader/MoreMenu';
import { i18n } from '@/i18n';

const state = vi.hoisted(() => ({ rewind: true, compaction: true as boolean | undefined }));
vi.mock('@/contexts/CliConfigContext', () => ({ useCliConfigOrNull: () => ({ controlResponse: { response: { response: { capabilities: { rewind: state.rewind, compaction: state.compaction, fork: false } } } } }) }));
vi.mock('../NativeCheckpointsDialog', () => ({ NativeCheckpointsDialog: () => <div role="dialog">Native checkpoints</div> }));
vi.mock('../NativeCompactionDialog', () => ({ NativeCompactionDialog: () => <div role="dialog">Native compaction</div> }));
vi.mock('../NativeTurnInspectorDialog', () => ({ NativeTurnInspectorDialog: () => <div role="dialog">Native turn inspector</div> }));
vi.mock('../ConversationToolsPanel', () => ({ ConversationToolsPanel: () => <div role="dialog">Conversation search</div> }));
beforeEach(() => { state.rewind = true; state.compaction = true; });
afterEach(cleanup);

/** The chat's tools are rows of the ⋮ menu; the dialog they open outlives the menu. */
async function openMenu(harness: HarnessId) {
  const user = userEvent.setup();
  render(<ChatHarnessContext.Provider value={harness}><MoreMenu /></ChatHarnessContext.Provider>);
  await user.click(screen.getByRole('button', { name: 'More' }));
  return user;
}

const checkpoints = () => i18n.t('checkpoints.title', { ns: 'chat' });
const compaction = () => i18n.t('compaction.title', { ns: 'chat' });
const turns = () => i18n.t('turnInspector.title', { ns: 'chat' });

describe('native conversation tools entry', () => {
  it('opens checkpoints with native rewind enabled and fork disabled', async () => {
    const user = await openMenu('native');
    await user.click(screen.getByRole('menuitem', { name: checkpoints() }));
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    expect(await screen.findByRole('dialog')).toHaveTextContent('Native checkpoints');
  });
  it('honors a backend that disables native rewind', async () => {
    state.rewind = false;
    await openMenu('native');
    expect(screen.getByRole('menuitem', { name: checkpoints() })).toBeDisabled();
  });
  it('opens the visible compaction action independently of checkpoints', async () => {
    state.rewind = false;
    const user = await openMenu('native');
    const row = screen.getByRole('menuitem', { name: compaction() });
    expect(row).toBeEnabled();
    await user.click(row);
    expect(await screen.findByRole('dialog')).toHaveTextContent('Native compaction');
  });
  it.each([false, undefined])('requires advertised native compaction capability (%s)', async value => {
    state.compaction = value;
    await openMenu('native');
    expect(screen.getByRole('menuitem', { name: compaction() })).toBeDisabled();
  });
  it('opens the turn inspector on a native chat only', async () => {
    const user = await openMenu('native');
    await user.click(screen.getByRole('menuitem', { name: turns() }));
    expect(await screen.findByRole('dialog')).toHaveTextContent('Native turn inspector');
  });
  it('keeps Claude conversation tools and compact routing untouched', async () => {
    const user = await openMenu('claude');
    expect(screen.queryByRole('menuitem', { name: turns() })).not.toBeInTheDocument();
    expect(screen.queryByRole('menuitem', { name: compaction() })).not.toBeInTheDocument();
    expect(screen.queryByRole('menuitem', { name: checkpoints() })).not.toBeInTheDocument();
    await user.click(screen.getByRole('menuitem', { name: /Search conversations and bookmarks/ }));
    expect(await screen.findByRole('dialog')).toHaveTextContent('Conversation search');
  });
  it('offers native chats the same conversation search and bookmarks panel', async () => {
    const user = await openMenu('native');
    expect(screen.getByRole('menuitem', { name: checkpoints() })).toBeInTheDocument();
    await user.click(screen.getByRole('menuitem', { name: /Search conversations and bookmarks/ }));
    expect(await screen.findByRole('dialog')).toHaveTextContent('Conversation search');
  });
});

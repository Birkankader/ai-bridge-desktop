import { type ReactNode } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import toast from 'react-hot-toast';
import { SendActionMenu } from '../message-renderers/components/SendActionMenu';
import { SendActionsContext, type SendActionsValue } from '../SendActionsContext';
import { SectionFoldContext, SectionKeyContext, type SectionFoldValue } from '../SectionFoldContext';
import { useSendActions } from '../useSendActions';
import { i18n } from '@/i18n';
import { MessageType, engineCapabilitiesFor } from '@/shared';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import type { LoadedMessageDto } from '@/types';

const bridge = { send: vi.fn() };
const api = { sessions: { load: vi.fn() } };
const session = { currentSessionId: 'session-a', workingDirectory: '/fixture', addNewSession: vi.fn(),
  sessions: [{ id: 'session-a', title: 'Original session' }] };
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => bridge }));
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => api }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => session }));
vi.mock('react-hot-toast', () => ({ default: { success: vi.fn(), error: vi.fn() } }));

const label = (key: string) => i18n.t(`sendActions.${key}`, { ns: 'chat' });
const menuLabel = label('menuLabel');
const forkLabel = label('forkConversation');
const rewindLabel = label('rewindCode');
const combinedLabel = label('forkAndRewind');

function actions({ canFork = true, canRewind = true } = {}) {
  return { canFork: vi.fn((_uuid: string) => canFork), canRewind: vi.fn((_uuid: string) => canRewind),
    forkConversation: vi.fn(), rewindCode: vi.fn(), forkAndRewind: vi.fn() } satisfies SendActionsValue;
}

function menus(count = 1, key = 'send', fold: SectionFoldValue = { isCollapsed: () => false, toggle: vi.fn() }) {
  return <SectionFoldContext.Provider value={fold}>
    {Array.from({ length: count }, (_, index) => <SectionKeyContext.Provider key={index} value={`${key}-${index}`}>
      <SendActionMenu />
    </SectionKeyContext.Provider>)}
  </SectionFoldContext.Provider>;
}

function LiveActions({ messages, children, openNative, supported }: { messages: LoadedMessageDto[]; children: ReactNode; openNative?: (messageId: string, onUndone?: () => void) => void; supported?: { fork: boolean; rewind: boolean } }) {
  const value = useSendActions(messages, openNative, undefined, supported);
  return <SendActionsContext.Provider value={value}>{children}</SendActionsContext.Provider>;
}

beforeEach(() => {
  vi.clearAllMocks();
  bridge.send.mockResolvedValue({ status: 'ok', sessionId: 'forked-session' });
  api.sessions.load.mockResolvedValue(undefined);
});
afterEach(cleanup);

describe('SendActionMenu streaming subscriptions', () => {
  it('offers native fork next to file rewind but never the combined row', async () => {
    const user = userEvent.setup();
    const value = { ...actions({ canFork: true, canRewind: true }), nativeRewind: true };
    render(<SendActionsContext.Provider value={value}>{menus()}</SendActionsContext.Provider>);
    await user.click(screen.getByRole('button', { name: menuLabel }));
    expect(screen.getByRole('menuitem', { name: forkLabel })).toBeVisible();
    expect(screen.queryByRole('menuitem', { name: combinedLabel })).not.toBeInTheDocument();
    await user.click(screen.getByRole('menuitem', { name: label('restoreFilesToHere') }));
    expect(value.rewindCode).toHaveBeenCalledWith('send-0');
  });
  it('offers the one-step undo where a native chat can both restore and fork', async () => {
    const user = userEvent.setup();
    const value = { ...actions({ canFork: true, canRewind: true }), nativeRewind: true, undoTurn: vi.fn() };
    render(<SendActionsContext.Provider value={value}>{menus()}</SendActionsContext.Provider>);
    await user.click(screen.getByRole('button', { name: menuLabel }));
    await user.click(screen.getByRole('menuitem', { name: i18n.t('undoTurn.menu', { ns: 'chat' }) }));
    expect(value.undoTurn).toHaveBeenCalledWith('send-0');
  });
  it.each([
    ['cannot restore', { canFork: true, canRewind: false }, true],
    ['cannot fork', { canFork: false, canRewind: true }, true],
    ['is an external agent', { canFork: true, canRewind: true }, false],
  ])('leaves the undo out when the turn %s', async (_name, can, nativeRewind) => {
    const user = userEvent.setup();
    const value = { ...actions(can), nativeRewind, undoTurn: vi.fn() };
    render(<SendActionsContext.Provider value={value}>{menus()}</SendActionsContext.Provider>);
    await user.click(screen.getByRole('button', { name: menuLabel }));
    expect(screen.queryByRole('menuitem', { name: i18n.t('undoTurn.menu', { ns: 'chat' }) })).not.toBeInTheDocument();
  });
  it('does no eligibility work for closed menus when the transcript context repeatedly changes', () => {
    // Keep this subtree stable: only the live context changes, as it does when
    // React.memo retains historical message bubbles during a streaming delta.
    const children = menus(32);
    const tree = (value: SendActionsValue) => <SendActionsContext.Provider value={value}>{children}</SendActionsContext.Provider>;
    const initial = actions();
    const view = render(tree(initial));
    expect(screen.getAllByRole('button', { name: menuLabel })).toHaveLength(32);
    expect(initial.canFork).not.toHaveBeenCalled();
    expect(initial.canRewind).not.toHaveBeenCalled();
    for (let delta = 0; delta < 8; delta++) {
      const changed = actions();
      view.rerender(tree(changed));
      expect(changed.canFork).not.toHaveBeenCalled();
      expect(changed.canRewind).not.toHaveBeenCalled();
    }
  });

  it('queries only the opened section and uses the latest actions while it stays open', async () => {
    const user = userEvent.setup();
    const children = menus(4);
    const tree = (value: SendActionsValue) => <SendActionsContext.Provider value={value}>{children}</SendActionsContext.Provider>;
    const initial = actions({ canFork: false, canRewind: false });
    const view = render(tree(initial));
    await user.click(screen.getAllByRole('button', { name: menuLabel })[2]);
    expect(screen.getByRole('menuitem', { name: label('collapseReply') })).toBeVisible();
    expect(screen.queryByRole('menuitem', { name: forkLabel })).not.toBeInTheDocument();
    expect(initial.canFork.mock.calls.length).toBeGreaterThan(0);
    expect(initial.canFork.mock.calls.every(([key]) => key === 'send-2')).toBe(true);
    expect(initial.canRewind.mock.calls.every(([key]) => key === 'send-2')).toBe(true);

    const changed = actions();
    view.rerender(tree(changed));
    expect(await screen.findByRole('menuitem', { name: rewindLabel })).toBeVisible();
    expect(changed.canFork.mock.calls.every(([key]) => key === 'send-2')).toBe(true);
    await user.click(screen.getByRole('menuitem', { name: combinedLabel }));
    expect(changed.forkAndRewind).toHaveBeenCalledWith('send-2');
    expect(initial.forkAndRewind).not.toHaveBeenCalled();
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
  });

  it('unsubscribes on outside close and reads the current capabilities when reopened', async () => {
    const user = userEvent.setup();
    const children = <>{menus()}<button type="button">Outside</button></>;
    const tree = (value: SendActionsValue) => <SendActionsContext.Provider value={value}>{children}</SendActionsContext.Provider>;
    const view = render(tree(actions()));
    await user.click(screen.getByRole('button', { name: menuLabel }));
    expect(screen.getByRole('menuitem', { name: rewindLabel })).toBeVisible();
    await user.click(screen.getByRole('button', { name: 'Outside' }));
    await waitFor(() => expect(screen.queryByRole('menu')).not.toBeInTheDocument());

    const changed = actions({ canRewind: false });
    view.rerender(tree(changed));
    expect(changed.canFork).not.toHaveBeenCalled();
    expect(changed.canRewind).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: menuLabel }));
    expect(screen.getByRole('menuitem', { name: forkLabel })).toBeVisible();
    expect(screen.queryByRole('menuitem', { name: rewindLabel })).not.toBeInTheDocument();
    await user.click(screen.getByRole('menuitem', { name: forkLabel }));
    expect(changed.forkConversation).toHaveBeenCalledWith('send-0');
  });

  it('retains collapse without an actions provider and hides a non-section menu', async () => {
    const user = userEvent.setup();
    const fold = { isCollapsed: () => true, toggle: vi.fn() };
    const view = render(menus(1, 'folded', fold));
    await user.click(screen.getByRole('button', { name: menuLabel }));
    expect(screen.queryByRole('menuitem', { name: forkLabel })).not.toBeInTheDocument();
    await user.click(screen.getByRole('menuitem', { name: label('expandReply') }));
    expect(fold.toggle).toHaveBeenCalledWith('folded-0');
    expect(screen.queryByRole('menu')).not.toBeInTheDocument();
    view.rerender(<SectionFoldContext.Provider value={fold}><SendActionMenu /></SectionFoldContext.Provider>);
    expect(screen.queryByRole('button', { name: menuLabel })).not.toBeInTheDocument();
  });
});

describe('SendActionMenu with real transcript actions', () => {
  const prompt = (extra: Partial<LoadedMessageDto> = {}): LoadedMessageDto => ({
    type: LoadedMessageType.User, uuid: 'msg-local-0', message: { role: MessageRole.User, content: 'Original prompt' }, ...extra,
  } as LoadedMessageDto);
  const snapshot = (messageId: string): LoadedMessageDto => ({
    type: LoadedMessageType.FileHistorySnapshot, messageId, snapshot: { messageId, trackedFileBackups: {} },
  } as unknown as LoadedMessageDto);

  it('branches a native recorded send through the native request and keeps CLI rewind out', async () => {
    const user = userEvent.setup(); const openNative = vi.fn();
    const messages = [prompt({ runtimeId: 'native', uuid: 'native-send-0' }), { type: LoadedMessageType.System, nativeEvents: [{ schemaVersion: 1, runtimeId: 'native', sessionId: 'session-a', runId: 'native-run', seq: 1,
      timestamp: '2026-10-28T12:00:00Z', event: { type: 'turn_started', messageId: 'native-send-0', content: 'Original prompt' } }] } as LoadedMessageDto];
    render(<LiveActions messages={messages} openNative={openNative}>{menus(1, 'native-send')}</LiveActions>);
    await user.click(screen.getByRole('button', { name: menuLabel }));
    expect(screen.getByRole('menuitem', { name: forkLabel })).toBeVisible();
    expect(screen.queryByRole('menuitem', { name: combinedLabel })).not.toBeInTheDocument();
    await user.click(screen.getByRole('menuitem', { name: label('restoreFilesToHere') }));
    expect(openNative).toHaveBeenCalledWith('native-send-0');
    expect(bridge.send).not.toHaveBeenCalled();

    await user.click(screen.getByRole('button', { name: menuLabel }));
    await user.click(screen.getByRole('menuitem', { name: forkLabel }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.FORK_NATIVE_SESSION,
      { sessionId: 'session-a', messageId: 'native-send-0', workingDir: '/fixture' }));
    await waitFor(() => expect(session.addNewSession).toHaveBeenCalledWith('forked-session', 'Original session', { promptText: 'Original prompt' }));
  });

  describe('undoing a native turn', () => {
    const native = () => [prompt({ runtimeId: 'native', uuid: 'native-send-0' }), { type: LoadedMessageType.System, nativeEvents: [{ schemaVersion: 1, runtimeId: 'native', sessionId: 'session-a', runId: 'native-run', seq: 1,
      timestamp: '2026-10-28T12:00:00Z', event: { type: 'turn_started', messageId: 'native-send-0', content: 'Original prompt' } }] } as LoadedMessageDto];
    const openUndo = async (openNative: (messageId: string, onUndone?: () => void) => void) => {
      const user = userEvent.setup();
      render(<LiveActions messages={native()} openNative={openNative}>{menus(1, 'native-send')}</LiveActions>);
      await user.click(screen.getByRole('button', { name: menuLabel }));
      await user.click(screen.getByRole('menuitem', { name: i18n.t('undoTurn.menu', { ns: 'chat' }) }));
    };

    it('asks the restore dialog first, and forks only when it reports the files are back', async () => {
      const openNative = vi.fn();
      await openUndo(openNative);

      // The dialog owns the preview, the confirmation and the restore. Nothing has been written or forked yet.
      expect(openNative).toHaveBeenCalledWith('native-send-0', expect.any(Function));
      expect(bridge.send).not.toHaveBeenCalled();

      (openNative.mock.calls[0][1] as () => void)();

      await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.FORK_NATIVE_SESSION,
        { sessionId: 'session-a', messageId: 'native-send-0', workingDir: '/fixture' }));
      await waitFor(() => expect(session.addNewSession).toHaveBeenCalledWith('forked-session', 'Original session', { promptText: 'Original prompt' }));
    });

    it('says the files are back and the conversation is not when the fork fails', async () => {
      const openNative = vi.fn();
      bridge.send.mockRejectedValue(new Error('journal busy'));
      await openUndo(openNative);

      (openNative.mock.calls[0][1] as () => void)();

      await waitFor(() => expect(toast.error).toHaveBeenCalledWith(i18n.t('undoTurn.forkFailed', { ns: 'chat' })));
      expect(session.addNewSession).not.toHaveBeenCalled();
    });
  });

  it('updates a local send after SEND_RECORDED and honors a negative rewind override', async () => {
    const user = userEvent.setup();
    const children = menus(1, 'msg-local');
    const tree = (messages: LoadedMessageDto[]) => <LiveActions messages={messages}>{children}</LiveActions>;
    const view = render(tree([prompt()]));
    await user.click(screen.getByRole('button', { name: menuLabel }));
    expect(screen.queryByRole('menuitem', { name: forkLabel })).not.toBeInTheDocument();
    view.rerender(tree([prompt({ cliUuid: 'recorded-send', canRewind: false }), snapshot('recorded-send')]));
    expect(screen.getByRole('menuitem', { name: forkLabel })).toBeVisible();
    expect(screen.queryByRole('menuitem', { name: rewindLabel })).not.toBeInTheDocument();
    await user.click(screen.getByRole('menuitem', { name: forkLabel }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.FORK_SESSION,
      { sessionId: 'session-a', sendUuid: 'recorded-send', workingDir: '/fixture' }));
    expect(session.addNewSession).toHaveBeenCalledWith('forked-session', 'Original session', { promptText: 'Original prompt' });
  });

  it('offers neither fork nor rewind for a runtime that can do neither (OpenCode, DeepSeek)', async () => {
    const user = userEvent.setup();
    const recorded = prompt({ cliUuid: 'recorded-send', canRewind: true });
    const supported = engineCapabilitiesFor('opencode', { fork: true, rewind: true });
    render(<LiveActions messages={[recorded, snapshot('recorded-send')]} supported={{ fork: supported.fork, rewind: supported.rewind }}>{menus(1, 'msg-local')}</LiveActions>);
    await user.click(screen.getByRole('button', { name: menuLabel }));
    expect(screen.getByRole('menuitem', { name: label('collapseReply') })).toBeVisible();
    expect(screen.queryByRole('menuitem', { name: forkLabel })).not.toBeInTheDocument();
    expect(screen.queryByRole('menuitem', { name: rewindLabel })).not.toBeInTheDocument();
    expect(screen.queryByRole('menuitem', { name: combinedLabel })).not.toBeInTheDocument();
  });

  it('offers rewind for an empty-backup checkpoint and removes it when history changes', async () => {
    const user = userEvent.setup();
    const children = menus(1, 'msg-local');
    const recorded = prompt({ cliUuid: 'recorded-send' });
    const tree = (messages: LoadedMessageDto[]) => <LiveActions messages={messages}>{children}</LiveActions>;
    const view = render(tree([recorded, snapshot('recorded-send')]));
    await user.click(screen.getByRole('button', { name: menuLabel }));
    expect(screen.getByRole('menuitem', { name: rewindLabel })).toBeVisible();
    view.rerender(tree([recorded, snapshot('other-send')]));
    expect(screen.queryByRole('menuitem', { name: rewindLabel })).not.toBeInTheDocument();
    view.rerender(tree([prompt({ cliUuid: 'recorded-send', canRewind: true })]));
    await user.click(screen.getByRole('menuitem', { name: rewindLabel }));
    await waitFor(() => expect(bridge.send).toHaveBeenCalledWith(MessageType.REWIND_CODE,
      { sessionId: 'session-a', sendUuid: 'recorded-send', workingDir: '/fixture' }));
    expect(session.addNewSession).not.toHaveBeenCalled();
  });
});

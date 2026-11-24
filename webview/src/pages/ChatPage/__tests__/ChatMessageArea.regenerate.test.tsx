import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { MemoryRouter } from 'react-router-dom';
import { fireEvent, render, screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { ChatMessageArea } from '../ChatMessageArea';
import type { LoadedMessageDto } from '../../../types';
import { LoadedMessageType, MessageRole } from '../../../dto/common';
import { i18n } from '@/i18n';
import type { EngineEvent, EngineEventEnvelope } from '@/shared';

/**
 * Regenerate and Edit and resend on a built-in chat's last send, through the real bubbles: the
 * checkpoint dialog is a stub that reports its mode and lets the test finish the restore, and the
 * chat stream's `sendMessage` is the thing asserted on.
 */
const REGENERATE = i18n.t('regenerate.buttonLabel', { ns: 'chat' });
const EDIT = i18n.t('editLast.menu', { ns: 'chat' });
const SEND = i18n.t('editLast.send', { ns: 'chat' });

const mockSessionContext = {
  workingDirectory: '/test/path' as string | null,
  setWorkingDirectory: vi.fn(),
  sessions: [] as Array<{ id: string; title: string }>,
  currentSessionId: 'chat' as string | null,
  currentSessionHarness: 'native' as string,
  inputMode: 'default',
  addNewSession: vi.fn(),
};
const sendMessage = vi.fn().mockResolvedValue(true);
const mockChatStreamContext = { messages: [] as LoadedMessageDto[], retry: vi.fn(), sendMessage };

vi.mock('../../../contexts/SessionContext', () => ({ useSessionContext: () => mockSessionContext }));
vi.mock('../../../contexts/ChatStreamContext', () => ({ useChatStreamContext: () => mockChatStreamContext }));
vi.mock('@/contexts/CliConfigContext', () => ({
  useCliConfig: () => ({ controlResponse: null }),
  useCliConfigOrNull: () => ({ controlResponse: { response: { response: { capabilities: { rewind: true } } } } }),
}));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: vi.fn().mockResolvedValue({ status: 'ok' }) }) }));
const owner = vi.hoisted(() => ({ parent: null as null | { rootSessionId: string }, settled: true }));
vi.mock('@/hooks/useSessionParent', () => ({ useSessionParentState: () => owner }));
vi.mock('@/contexts/ApiContext', () => ({ useApi: () => ({ sessions: { load: vi.fn() } }) }));
vi.mock('@/components/ConversationTools/NativeCheckpointsDialog', () => ({
  NativeCheckpointsDialog: (props: { mode?: string; messageId?: string; onUndone?: (restored?: boolean) => void }) => (
    <div data-testid="checkpoints" data-mode={props.mode} data-message={props.messageId}>
      <button type="button" onClick={() => props.onUndone?.(true)}>finish restore</button>
    </div>
  ),
}));

const now = new Date().toISOString();
const frame = (seq: number, runId: string, event: EngineEvent): EngineEventEnvelope => ({
  schemaVersion: 1, runtimeId: 'native', sessionId: 'chat', runId, seq, timestamp: now, event,
});
const send = (uuid: string, text: string, native = true): LoadedMessageDto => ({
  uuid, type: LoadedMessageType.User, message: { role: MessageRole.User, content: text }, timestamp: now,
  ...(native ? { runtimeId: 'native' as const } : {}),
});
const reply = (uuid: string, text: string, native = true): LoadedMessageDto => ({
  uuid, type: LoadedMessageType.Assistant, message: { role: MessageRole.Assistant, content: text }, timestamp: now,
  ...(native ? { runtimeId: 'native' as const } : {}),
});
const journal = (events: EngineEventEnvelope[]): LoadedMessageDto => ({
  uuid: 'native-journal:chat', type: LoadedMessageType.System, runtimeId: 'native', nativeEvents: events,
});
/** Two ended turns of a built-in chat. */
function chat(extra: EngineEventEnvelope[] = []): LoadedMessageDto[] {
  return [
    send('msg-1-aaa', 'first question'), reply('a1', 'first answer'),
    send('msg-2-bbb', 'second question'), reply('a2', 'second answer'),
    journal([
      frame(1, 'run-1', { type: 'turn_started', messageId: 'msg-1-aaa', content: 'first question' }),
      frame(2, 'run-1', { type: 'turn_ended', status: 'completed' }),
      frame(3, 'run-2', { type: 'turn_started', messageId: 'msg-2-bbb', content: 'second question' }),
      frame(4, 'run-2', { type: 'turn_ended', status: 'failed' }),
      ...extra,
    ]),
  ];
}

const renderArea = (messages: LoadedMessageDto[], isStreaming = false) => render(
  <MemoryRouter>
    <ChatMessageArea isStreaming={isStreaming} mergedMessages={messages} hasMore={false} isLoadingMore={false} onLoadMore={vi.fn()} />
  </MemoryRouter>,
);

async function openMenuOn(user: ReturnType<typeof userEvent.setup>, sendText: string) {
  const button = screen.getByText(sendText).closest('.group')!.querySelector('button[aria-haspopup="menu"]');
  expect(button).not.toBeNull();
  await user.click(button!);
}

beforeEach(() => {
  vi.clearAllMocks();
  sendMessage.mockResolvedValue(true);
  Element.prototype.scrollIntoView = vi.fn();
  mockSessionContext.currentSessionHarness = 'native';
  owner.parent = null;
  owner.settled = true;
  vi.spyOn(console, 'log').mockImplementation(() => {});
});
afterEach(() => {
  vi.restoreAllMocks();
  document.body.innerHTML = '';
});

describe('Regenerate the last reply', () => {
  it('is drawn once, under the last ended send, and asks the restore before it sends', async () => {
    const user = userEvent.setup();
    renderArea(chat());
    expect(screen.getAllByRole('button', { name: REGENERATE })).toHaveLength(1);
    await user.click(screen.getByRole('button', { name: REGENERATE }));
    const dialog = screen.getByTestId('checkpoints');
    expect(dialog).toHaveAttribute('data-mode', 'regenerate');
    expect(dialog).toHaveAttribute('data-message', 'msg-2-bbb');
    // Nothing is sent until the restore says it is done.
    expect(sendMessage).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'finish restore' }));
    expect(sendMessage).toHaveBeenCalledTimes(1);
    expect(sendMessage).toHaveBeenCalledWith('second question', 'default', [], [],
      expect.objectContaining({ withdrawMessageId: 'msg-2-bbb' }));
    expect(screen.queryByTestId('checkpoints')).not.toBeInTheDocument();
  });

  it.each([
    ['while a turn streams', () => renderArea(chat(), true)],
    ['for an external agent chat', () => {
      mockSessionContext.currentSessionHarness = 'claude';
      return renderArea([send('u1', 'hello', false), reply('r1', 'hi', false)]);
    }],
    ['while the last turn has not ended', () => renderArea([
      send('msg-1-aaa', 'first question'), reply('a1', 'so far'),
      journal([frame(1, 'run-1', { type: 'turn_started', messageId: 'msg-1-aaa', content: 'first question' })]),
    ])],
    ['after the turn was already replaced', () => renderArea(chat([
      frame(5, 'withdrawal', { type: 'turn_withdrawn', messageId: 'msg-2-bbb', withdrawnRunId: 'run-2', reason: 'edit' }),
    ]))],
    ['for a turn the app started', () => renderArea([
      send('msg-1-aaa', 'keep going'), reply('a1', 'done'),
      journal([
        frame(1, 'run-1', { type: 'turn_started', messageId: 'msg-1-aaa', content: 'keep going', origin: 'goal' }),
        frame(2, 'run-1', { type: 'turn_ended', status: 'completed' }),
      ]),
    ])],
  ])('is not offered %s', (_name, draw) => {
    draw();
    expect(screen.queryByRole('button', { name: REGENERATE })).not.toBeInTheDocument();
  });
});

describe('Copy the last reply', () => {
  const COPY = i18n.t('lastReply.copyLabel', { ns: 'chat' });
  const clipboard = (writeText = vi.fn().mockResolvedValue(undefined)) => {
    Object.defineProperty(navigator, 'clipboard', { value: { writeText }, configurable: true });
    return writeText;
  };

  it('copies the last text the agent wrote, in a built-in chat and in another agent\'s', async () => {
    const writeText = clipboard();
    const { unmount } = renderArea(chat());
    expect(screen.getAllByRole('button', { name: COPY })).toHaveLength(1);
    fireEvent.click(screen.getByRole('button', { name: COPY }));
    expect(writeText).toHaveBeenCalledWith('second answer');
    expect(await screen.findByText(i18n.t('lastReply.copied', { ns: 'chat' }))).toBeInTheDocument();
    unmount();
    // Another agent's chat has no Regenerate, but its reply can still be copied.
    mockSessionContext.currentSessionHarness = 'claude';
    renderArea([send('u1', 'hello', false), reply('r1', 'hi there', false)]);
    expect(screen.queryByRole('button', { name: REGENERATE })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: COPY }));
    expect(writeText).toHaveBeenLastCalledWith('hi there');
  });

  it('is not offered while a turn streams, nor for a send with no reply text yet', () => {
    clipboard();
    const { unmount } = renderArea(chat(), true);
    expect(screen.queryByRole('button', { name: COPY })).not.toBeInTheDocument();
    unmount();
    mockSessionContext.currentSessionHarness = 'claude';
    renderArea([send('u1', 'hello', false)]);
    expect(screen.queryByRole('button', { name: COPY })).not.toBeInTheDocument();
  });
});

describe('Regenerate in a delegated child, and while the editor is open', () => {
  it('is not offered in a child chat, nor before it is known whether the chat is one', () => {
    owner.parent = { rootSessionId: 'root' };
    const { unmount } = renderArea(chat());
    expect(screen.queryByRole('button', { name: REGENERATE })).not.toBeInTheDocument();
    unmount();
    owner.parent = null;
    owner.settled = false;
    renderArea(chat());
    expect(screen.queryByRole('button', { name: REGENERATE })).not.toBeInTheDocument();
  });

  it('is replaced by the editor while a message is being edited', async () => {
    const user = userEvent.setup();
    renderArea(chat());
    await openMenuOn(user, 'second question');
    await user.click(screen.getByRole('menuitem', { name: EDIT }));
    expect(screen.getByRole('textbox')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: REGENERATE })).not.toBeInTheDocument();
    await user.keyboard('{Escape}');
    expect(screen.getByRole('button', { name: REGENERATE })).toBeInTheDocument();
  });
});

describe('Edit and resend', () => {
  it('is in the menu of the last send only', async () => {
    const user = userEvent.setup();
    renderArea(chat());
    await openMenuOn(user, 'first question');
    expect(screen.queryByRole('menuitem', { name: EDIT })).not.toBeInTheDocument();
    await user.keyboard('{Escape}');
    await openMenuOn(user, 'second question');
    expect(screen.getByRole('menuitem', { name: EDIT })).toBeVisible();
  });

  it('turns the bubble into an editor that Escape closes without sending', async () => {
    const user = userEvent.setup();
    renderArea(chat());
    await openMenuOn(user, 'second question');
    await user.click(screen.getByRole('menuitem', { name: EDIT }));
    const editor = screen.getByRole('textbox', { name: i18n.t('editLast.label', { ns: 'chat' }) });
    expect(editor).toHaveValue('second question');
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
    expect(sendMessage).not.toHaveBeenCalled();
    expect(screen.queryByTestId('checkpoints')).not.toBeInTheDocument();
  });

  it('sends the edited text after the restore, and Send stays off for an empty text', async () => {
    const user = userEvent.setup();
    renderArea(chat());
    await openMenuOn(user, 'second question');
    await user.click(screen.getByRole('menuitem', { name: EDIT }));
    const editor = screen.getByRole('textbox');
    await user.clear(editor);
    expect(screen.getByRole('button', { name: SEND })).toBeDisabled();
    await user.type(editor, 'a better question');
    await user.keyboard('{Control>}{Enter}{/Control}');
    expect(screen.getByTestId('checkpoints')).toHaveAttribute('data-mode', 'regenerate');
    // The editor stays until the restore has finished, so cancelling the dialog loses nothing.
    expect(screen.getByRole('textbox')).toBeInTheDocument();
    expect(sendMessage).not.toHaveBeenCalled();
    await user.click(screen.getByRole('button', { name: 'finish restore' }));
    expect(sendMessage).toHaveBeenCalledWith('a better question', 'default', [], [],
      expect.objectContaining({ withdrawMessageId: 'msg-2-bbb' }));
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
  });
});

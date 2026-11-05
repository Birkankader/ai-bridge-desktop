import type { ComponentProps } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { ChatMessageArea } from '../ChatMessageArea';
import { useSectionFoldValue, useSectionKey } from '../SectionFoldContext';
import { getTextContent, type LoadedMessageDto } from '@/types';
import { LoadedMessageType, MessageRole } from '@/dto/common';
import { MessageType } from '@/shared';
import { i18n } from '@/i18n';

const state = vi.hoisted(() => ({
  viewportRenders: vi.fn<(uuid?: string) => void>(),
  listeners: new Map<string, (near: boolean) => void>(),
  session: { currentSessionId: 'session-a', workingDirectory: '/fixture' },
  stream: { retry: vi.fn<(uuid: string) => void>() },
  send: vi.fn(),
}));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => state.session }));
vi.mock('@/contexts/ChatStreamContext', () => ({ useChatStreamContext: () => state.stream }));
vi.mock('@/hooks/useSessionParent', () => ({ useSessionParentState: () => ({ parent: null, settled: true }) }));
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send: state.send }) }));
vi.mock('../useSendActions', () => ({ useSendActions: () => null }));
vi.mock('../performance/useLowResourceMode', () => ({ useLowResourceMode: () => true }));
vi.mock('@/pages/ProjectSelectorPage', () => ({ ProjectSelectorPage: () => null }));
vi.mock('../EmptyState', () => ({ EmptyState: () => null }));
vi.mock('../StreamErrorBanner', () => ({ StreamErrorBanner: () => null }));
vi.mock('../StreamingIndicator/ApiRetryIndicator.tsx', () => ({ ApiRetryIndicator: () => null }));
vi.mock('../StreamingIndicator/RecoveryIndicator.tsx', () => ({ RecoveryIndicator: () => null }));
vi.mock('../performance/observeMessageViewport', () => ({
  observeMessageViewport: (element: HTMLElement, listener: (near: boolean) => void) => {
    const uuid = element.dataset.messageUuid!;
    state.listeners.set(uuid, listener);
    return () => { state.listeners.delete(uuid); };
  },
}));
vi.mock('../performance/MessageViewport', async importOriginal => {
  const actual = await importOriginal<typeof import('../performance/MessageViewport')>();
  return {
    // Count parent-driven viewport renders while keeping the real viewport's
    // selection/focus/visibility subscriptions and retained DOM behavior.
    MessageViewport: (props: ComponentProps<typeof actual.MessageViewport>) => {
      state.viewportRenders(props.messageUuid);
      return <actual.MessageViewport {...props} />;
    },
  };
});
vi.mock('../MessageBubble', () => ({
  // Minimal content avoids Markdown/tool costs, but uses the real fold context
  // and keeps a local draft to detect an accidental remount of the subtree.
  MessageBubble: ({ message, onRetry }: { message: LoadedMessageDto; onRetry?: (uuid: string) => void }) => {
    const fold = useSectionFoldValue();
    const section = useSectionKey();
    return <div>
      <span data-message-bullet data-testid={`text-${message.uuid}`}>{getTextContent(message)}</span>
      <input aria-label={`draft-${message.uuid}`} defaultValue="local draft" />
      {section !== null && <button type="button" aria-label={`fold-${message.uuid}`}
        onClick={event => { event.stopPropagation(); fold?.toggle(section); }}>Fold</button>}
      {message.type === LoadedMessageType.Assistant && <button type="button" aria-label={`retry-${message.uuid}`}
        onClick={event => { event.stopPropagation(); onRetry?.(message.uuid!); }}>Retry</button>}
    </div>;
  },
}));

const prompt = (uuid: string, text: string): LoadedMessageDto => ({ uuid, type: LoadedMessageType.User,
  message: { role: MessageRole.User, content: text } });
const reply = (uuid: string, text: string): LoadedMessageDto => ({ uuid, type: LoadedMessageType.Assistant,
  message: { role: MessageRole.Assistant, content: text } });
const history = () => [prompt('u', 'prompt'), ...Array.from({ length: 59 }, (_, i) => reply(`a-${i}`, `answer ${i}`))];
const onLoadMore = vi.fn();
const area = (messages: LoadedMessageDto[]) => <ChatMessageArea isStreaming mergedMessages={messages}
  hasMore={false} isLoadingMore={false} onLoadMore={onLoadMore} />;
const row = (uuid: string) => document.querySelector<HTMLElement>(`[data-message-uuid="${uuid}"]`)!;
const annotationLabel = i18n.t('conversationTools.annotation', { ns: 'aibridge' });

beforeEach(() => {
  vi.clearAllMocks();
  state.listeners.clear();
  state.session.currentSessionId = 'session-a';
  state.stream.retry = vi.fn();
  state.send.mockResolvedValue({ annotations: [] });
  vi.spyOn(document, 'hidden', 'get').mockReturnValue(false);
  vi.spyOn(console, 'log').mockImplementation(() => {});
  document.getSelection()?.removeAllRanges();
});
afterEach(() => {
  cleanup();
  document.getSelection()?.removeAllRanges();
  vi.restoreAllMocks();
});

describe('ChatMessageArea historical row reconciliation', () => {
  it('does no viewport render for unchanged history while each streaming tail update appears', () => {
    const original = history();
    const view = render(area(original));
    expect(state.viewportRenders).toHaveBeenCalledTimes(original.length);
    state.viewportRenders.mockClear();
    for (let delta = 1; delta <= 3; delta++) {
      view.rerender(area([...original.slice(0, -1), reply('a-58', `delta ${delta}`)]));
      expect(screen.getByTestId('text-a-58')).toHaveTextContent(`delta ${delta}`);
    }
    expect(state.viewportRenders.mock.calls).toEqual([['a-58'], ['a-58'], ['a-58']]);
    expect(screen.getByTestId('text-a-0')).toHaveTextContent('answer 0');
  });

  it('logs current full history and indices from memoized heads and replies after a prepend', () => {
    const head = prompt('u2', 'second prompt');
    const body = reply('a2', 'second reply');
    const view = render(area([head, body]));
    const current = [prompt('u1', 'first prompt'), reply('a1', 'first reply'), head, body, reply('tail', 'new tail')];
    state.viewportRenders.mockClear();
    view.rerender(area(current));
    expect(state.viewportRenders.mock.calls.map(([uuid]) => uuid)).not.toContain('u2');
    expect(state.viewportRenders.mock.calls.map(([uuid]) => uuid)).not.toContain('a2');
    fireEvent.click(screen.getByTestId('text-u2'));
    expect(console.log).toHaveBeenLastCalledWith(head, 2, current);
    fireEvent.click(screen.getByTestId('text-a2'));
    expect(console.log).toHaveBeenLastCalledWith(body, 3, current);
    const updated = [...current.slice(0, -1), reply('tail', 'updated tail')];
    view.rerender(area(updated));
    fireEvent.click(screen.getByTestId('text-tail'));
    expect(console.log).toHaveBeenLastCalledWith(updated[updated.length - 1], 4, updated);
  });

  it('updates folded replies, preserves local DOM, and resumes the distant viewport on expand', () => {
    const original = history();
    const view = render(area(original));
    const draft = screen.getByLabelText('draft-a-0');
    fireEvent.change(draft, { target: { value: 'keep this tool draft' } });
    act(() => state.listeners.get('a-0')!(false));
    const changed = [original[0], reply('a-0', 'arrived while distant'), ...original.slice(2)];
    view.rerender(area(changed));
    expect(screen.getByTestId('text-a-0')).toHaveTextContent('answer 0');
    fireEvent.click(screen.getByLabelText('fold-u'));
    expect(screen.getByTestId('text-a-0')).toHaveTextContent('arrived while distant');
    expect(screen.getByTestId('text-a-0')).not.toBeVisible();
    expect(state.listeners.has('a-0')).toBe(false);
    const latest = [...changed, reply('extra', 'arrived while folded')];
    view.rerender(area(latest));
    expect(screen.getByTestId('text-extra')).not.toBeVisible();
    expect(screen.getByRole('button', { name: i18n.t('sendActions.collapsedReplyCount', { ns: 'chat', count: 60 }) })).toBeVisible();
    fireEvent.click(screen.getByLabelText('fold-u'));
    expect(state.listeners.has('a-0')).toBe(true);
    act(() => state.listeners.get('a-0')!(true));
    expect(screen.getByTestId('text-a-0')).toBeVisible();
    expect(screen.getByLabelText('draft-a-0')).toBe(draft);
    expect(draft).toHaveValue('keep this tool draft');
  });

  it('lets selection wake a memoized distant row without waking its untouched neighbour', () => {
    const original = history();
    const view = render(area(original));
    act(() => { state.listeners.get('a-0')!(false); state.listeners.get('a-1')!(false); });
    view.rerender(area([original[0], reply('a-0', 'selected newest'), reply('a-1', 'neighbour newest'), ...original.slice(3)]));
    expect(screen.getByTestId('text-a-0')).toHaveTextContent('answer 0');
    const range = document.createRange();
    range.selectNodeContents(row('a-0'));
    act(() => { document.getSelection()!.addRange(range); document.dispatchEvent(new Event('selectionchange')); });
    expect(screen.getByTestId('text-a-0')).toHaveTextContent('selected newest');
    expect(row('a-0')).not.toHaveAttribute('data-message-suspended');
    expect(screen.getByTestId('text-a-1')).toHaveTextContent('answer 1');
    expect(row('a-1')).toHaveAttribute('data-message-suspended', 'true');
  });

  it('uses a changed retry callback instead of retaining the old row props', () => {
    const messages = [prompt('u', 'prompt'), reply('a', 'reply')];
    const oldRetry = state.stream.retry;
    const view = render(area(messages));
    state.stream.retry = vi.fn();
    view.rerender(area(messages));
    fireEvent.click(screen.getByLabelText('retry-a'));
    expect(state.stream.retry).toHaveBeenCalledWith('a');
    expect(oldRetry).not.toHaveBeenCalled();
  });

  it('retains an open annotation draft across streaming/folding and refreshes its session target', async () => {
    const original = history();
    const view = render(area(original));
    fireEvent.click(within(row('a-0')).getByRole('button', { name: annotationLabel }));
    const note = within(screen.getByRole('dialog')).getByRole('textbox');
    await waitFor(() => expect(note).toBeEnabled());
    fireEvent.change(note, { target: { value: 'unsaved annotation' } });
    const calls = state.send.mock.calls.length;
    const changed = [...original.slice(0, -1), reply('a-58', 'stream update')];
    view.rerender(area(changed));
    fireEvent.click(screen.getByLabelText('fold-u'));
    expect(within(screen.getByRole('dialog')).getByRole('textbox')).toBe(note);
    expect(note).toHaveValue('unsaved annotation');
    expect(state.send).toHaveBeenCalledTimes(calls);
    state.session.currentSessionId = 'session-b';
    view.rerender(area(changed));
    await waitFor(() => expect(state.send).toHaveBeenLastCalledWith(MessageType.GET_CONVERSATION_ANNOTATIONS,
      { workingDir: '/fixture', sessionId: 'session-b', messageUuid: 'a-0', limit: 1 }));
    await waitFor(() => expect(note).toBeEnabled());
    expect(note).toHaveValue('');
    view.unmount();
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(state.listeners.size).toBe(0);
  });
});

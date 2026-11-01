import { beforeEach, describe, expect, it, vi } from 'vitest';
import { act, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { MessageType, type ConversationSearchPage } from '@/shared';

const send = vi.fn();
const navigateToSession = vi.fn();
let workingDirectory = '/work';
vi.mock('@/contexts/BridgeContext', () => ({ useBridgeContext: () => ({ send }) }));
vi.mock('@/contexts/SessionContext', () => ({ useSessionContext: () => ({ workingDirectory, navigateToSession }) }));

import { ConversationToolsPanel } from '../ConversationToolsPanel';
import { ConversationAnnotationButton, ConversationAnnotationEditor, rememberBookmark } from '../ConversationAnnotationButton';

const target = { workingDir: '/work/nested', sessionId: 'session-a', messageUuid: 'assistant-42' };
const page: ConversationSearchPage = { results: [{ ...target, sourceMessageUuid: 'output-43', title: 'Migration conversation', role: 'user', snippet: 'needle in tool output' }], nextCursor: null, scannedFiles: 1, totalFiles: 1, skippedEntries: 0, scopeTruncated: false };
beforeEach(() => { send.mockReset(); navigateToSession.mockReset(); workingDirectory = '/work'; });

describe('conversation tools', () => {
  it('opens the correct project, session and exact message from a full-text result', async () => {
    send.mockResolvedValue(page);
    const close = vi.fn();
    render(<ConversationToolsPanel onClose={close} />);
    fireEvent.change(screen.getByRole('textbox', { name: /Search messages/i }), { target: { value: 'needle' } });
    fireEvent.click(screen.getByRole('button', { name: /^Search$/ }));
    await screen.findByText('Migration conversation');
    fireEvent.click(screen.getByText('Migration conversation'));
    expect(navigateToSession).toHaveBeenCalledWith('session-a', '/work/nested', { messageUuid: 'assistant-42' });
    expect(close).toHaveBeenCalled();
  });

  it('discards an old search response after the query changes', async () => {
    let resolve!: (value: ConversationSearchPage) => void;
    send.mockImplementation((type: string) => type === MessageType.SEARCH_CONVERSATIONS ? new Promise<ConversationSearchPage>((r) => { resolve = r; }) : Promise.resolve({}));
    render(<ConversationToolsPanel onClose={vi.fn()} />);
    const input = screen.getByRole('textbox', { name: /Search messages/i });
    fireEvent.change(input, { target: { value: 'needle' } });
    fireEvent.click(screen.getByRole('button', { name: /^Search$/ }));
    fireEvent.change(input, { target: { value: 'changed query' } });
    await act(async () => resolve(page));
    expect(screen.queryByText('Migration conversation')).not.toBeInTheDocument();
    expect(send).toHaveBeenCalledWith(MessageType.CANCEL_CONVERSATION_SEARCH, expect.objectContaining({ searchId: expect.any(String) }));
  });

  it('continues bounded empty work slices and displays later results', async () => {
    send.mockResolvedValueOnce({ ...page, results: [], nextCursor: 'cursor-next', scannedFiles: 0 }).mockResolvedValueOnce(page);
    render(<ConversationToolsPanel onClose={vi.fn()} />);
    fireEvent.change(screen.getByRole('textbox', { name: /Search messages/i }), { target: { value: 'needle' } });
    fireEvent.click(screen.getByRole('button', { name: /^Search$/ }));
    await screen.findByText('Migration conversation');
    expect(send).toHaveBeenNthCalledWith(2, MessageType.SEARCH_CONVERSATIONS, expect.objectContaining({ cursor: 'cursor-next' }));
    expect(send.mock.calls[1][1].searchId).toBe(send.mock.calls[0][1].searchId);
  });

  it('keeps one search identity across result pages and releases the remaining cursor on unmount', async () => {
    send.mockImplementation((type: string, payload: { cursor?: string }) => Promise.resolve(type === MessageType.SEARCH_CONVERSATIONS
      ? { ...page, nextCursor: payload.cursor ? 'cursor-third' : 'cursor-second' } : {}));
    const { unmount } = render(<ConversationToolsPanel onClose={vi.fn()} />);
    fireEvent.change(screen.getByRole('textbox', { name: /Search messages/i }), { target: { value: 'needle' } });
    fireEvent.click(screen.getByRole('button', { name: /^Search$/ }));
    fireEvent.click(await screen.findByRole('button', { name: 'Next results' }));
    await screen.findByRole('button', { name: 'Next results' });
    const searches = send.mock.calls.filter(([type]) => type === MessageType.SEARCH_CONVERSATIONS);
    expect(searches).toHaveLength(2);
    expect(searches[1][1]).toMatchObject({ searchId: searches[0][1].searchId, cursor: 'cursor-second' });
    expect(send.mock.calls.filter(([type]) => type === MessageType.CANCEL_CONVERSATION_SEARCH)).toHaveLength(0);
    unmount();
    expect(send).toHaveBeenLastCalledWith(MessageType.CANCEL_CONVERSATION_SEARCH, { searchId: searches[0][1].searchId });
  });

  it('cancels a previous page chain before starting a fresh search with the same query', async () => {
    send.mockImplementation((type: string) => Promise.resolve(type === MessageType.SEARCH_CONVERSATIONS
      ? { ...page, nextCursor: 'next-page' } : {}));
    render(<ConversationToolsPanel onClose={vi.fn()} />);
    fireEvent.change(screen.getByRole('textbox', { name: /Search messages/i }), { target: { value: 'needle' } });
    fireEvent.click(screen.getByRole('button', { name: /^Search$/ }));
    await screen.findByRole('button', { name: 'Next results' });
    const originalId = send.mock.calls[0][1].searchId;
    fireEvent.click(screen.getByRole('button', { name: /^Search$/ }));
    await screen.findByRole('button', { name: 'Next results' });
    expect(send).toHaveBeenNthCalledWith(2, MessageType.CANCEL_CONVERSATION_SEARCH, { searchId: originalId });
    expect(send.mock.calls[2][0]).toBe(MessageType.SEARCH_CONVERSATIONS);
    expect(send.mock.calls[2][1].searchId).not.toBe(originalId);
    expect(send.mock.calls[2][1].cursor).toBeUndefined();
  });

  it('releases a paused search exactly once on close and removes its unusable next-page action', async () => {
    send.mockImplementation((type: string) => Promise.resolve(type === MessageType.SEARCH_CONVERSATIONS
      ? { ...page, nextCursor: 'next-page' } : {}));
    const close = vi.fn();
    const { unmount } = render(<ConversationToolsPanel onClose={close} />);
    fireEvent.change(screen.getByRole('textbox', { name: /Search messages/i }), { target: { value: 'needle' } });
    fireEvent.click(screen.getByRole('button', { name: /^Search$/ }));
    await screen.findByRole('button', { name: 'Next results' });
    const id = send.mock.calls[0][1].searchId;
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(close).toHaveBeenCalledOnce();
    expect(screen.queryByRole('button', { name: 'Next results' })).not.toBeInTheDocument();
    unmount();
    expect(send.mock.calls.filter(([type]) => type === MessageType.CANCEL_CONVERSATION_SEARCH)).toEqual([
      [MessageType.CANCEL_CONVERSATION_SEARCH, { searchId: id }],
    ]);
  });

  it('clears the search identity when its final page is complete', async () => {
    send.mockResolvedValue(page);
    const { unmount } = render(<ConversationToolsPanel onClose={vi.fn()} />);
    fireEvent.change(screen.getByRole('textbox', { name: /Search messages/i }), { target: { value: 'needle' } });
    fireEvent.click(screen.getByRole('button', { name: /^Search$/ }));
    await screen.findByText('Migration conversation');
    unmount();
    expect(send.mock.calls.filter(([type]) => type === MessageType.CANCEL_CONVERSATION_SEARCH)).toHaveLength(0);
  });

  it('discards an in-flight search and its cursor when the IDE changes projects', async () => {
    let finish!: (value: ConversationSearchPage) => void;
    send.mockImplementation((type: string) => type === MessageType.SEARCH_CONVERSATIONS
      ? new Promise<ConversationSearchPage>(resolve => { finish = resolve; }) : Promise.resolve({}));
    const close = vi.fn();
    const { rerender } = render(<ConversationToolsPanel onClose={close} />);
    fireEvent.change(screen.getByRole('textbox', { name: /Search messages/i }), { target: { value: 'needle' } });
    fireEvent.click(screen.getByRole('button', { name: /^Search$/ }));
    workingDirectory = '/another-project';
    rerender(<ConversationToolsPanel onClose={close} />);
    await act(async () => { finish({ ...page, nextCursor: 'old-project-cursor' }); });
    expect(screen.queryByText('Migration conversation')).not.toBeInTheDocument();
    expect(screen.queryByText('Next results')).not.toBeInTheDocument();
    expect(send).toHaveBeenCalledWith(MessageType.CANCEL_CONVERSATION_SEARCH, expect.any(Object));
    fireEvent.click(screen.getByRole('button', { name: /^Search$/ }));
    expect(send).toHaveBeenLastCalledWith(MessageType.SEARCH_CONVERSATIONS, expect.objectContaining({ workingDir: '/another-project', cursor: undefined }));
  });

  it('persists the bookmark and decision text with navigation identifiers', async () => {
    send.mockResolvedValueOnce({ annotations: [], nextOffset: null }).mockResolvedValueOnce({ annotation: { ...target, bookmarked: true, note: 'Use a bounded cache' } });
    const close = vi.fn();
    render(<ConversationAnnotationEditor target={target} onClose={close} />);
    await waitFor(() => expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled());
    fireEvent.click(screen.getByRole('checkbox'));
    fireEvent.change(screen.getByRole('textbox'), { target: { value: 'Use a bounded cache' } });
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    await waitFor(() => expect(close).toHaveBeenCalled());
    expect(send).toHaveBeenCalledWith(MessageType.SAVE_CONVERSATION_ANNOTATION, { ...target, bookmarked: true, note: 'Use a bounded cache' });
  });

  it('prevents overwriting an annotation that could not be loaded', async () => {
    send.mockRejectedValue(new Error('Storage unavailable'));
    render(<ConversationAnnotationEditor target={target} onClose={vi.fn()} />);
    await screen.findByRole('alert');
    expect(screen.getByRole('button', { name: 'Save' })).toBeDisabled();
  });

  it('keeps annotation trigger and portal interactions from invoking the underlying message action', async () => {
    send.mockResolvedValue({ annotations: [], nextOffset: null });
    const messageAction = vi.fn();
    render(<div onClick={messageAction}><ConversationAnnotationButton sessionId="session-a" messageUuid="assistant-42" /></div>);
    fireEvent.click(screen.getByRole('button', { name: 'Bookmark and decision note' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled());
    fireEvent.click(screen.getByRole('checkbox'));
    fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(messageAction).not.toHaveBeenCalled();
  });

  it('keeps the bookmark icon out of the reading flow until hovered or focused, and visible once bookmarked', async () => {
    send.mockResolvedValue({ annotations: [], nextOffset: null });
    const { unmount } = render(<ConversationAnnotationButton sessionId="session-a" messageUuid="unbookmarked" />);
    const idle = screen.getByRole('button', { name: 'Bookmark and decision note' });
    // Hidden by class until the row is hovered/reached, never by removing focus.
    expect(idle.className).toContain('opacity-0');
    expect(idle.className).toContain('group-hover:opacity-100');
    expect(idle.className).toContain('group-focus-within:opacity-100');
    expect(idle.className).toContain('focus-visible:opacity-100');
    expect(idle).not.toHaveAttribute('data-bookmarked');
    unmount();

    rememberBookmark({ workingDir: '/work', sessionId: 'session-b', messageUuid: 'bookmarked' }, true);
    render(<ConversationAnnotationButton sessionId="session-b" messageUuid="bookmarked" />);
    const known = screen.getByRole('button', { name: 'Bookmark and decision note' });
    expect(known).toHaveAttribute('data-bookmarked', 'true');
    expect(known.className).not.toContain('opacity-0');
    rememberBookmark({ workingDir: '/work', sessionId: 'session-b', messageUuid: 'bookmarked' }, false);
  });

  it('ignores an old annotation load after the target changes and waits for the new target', async () => {
    let oldLoad!: (value: unknown) => void;
    let newLoad!: (value: unknown) => void;
    send.mockReturnValueOnce(new Promise(resolve => { oldLoad = resolve; }))
      .mockReturnValueOnce(new Promise(resolve => { newLoad = resolve; }));
    const close = vi.fn();
    const other = { ...target, messageUuid: 'assistant-new' };
    const { rerender } = render(<ConversationAnnotationEditor target={target} onClose={close} />);
    rerender(<ConversationAnnotationEditor target={other} onClose={close} />);
    await act(async () => { oldLoad({ annotations: [{ ...target, note: 'Old note', bookmarked: true }], nextOffset: null }); });
    expect(screen.getByRole('textbox')).toHaveValue('');
    expect(screen.getByRole('textbox')).toBeDisabled();
    await act(async () => { newLoad({ annotations: [{ ...other, note: 'Correct note', bookmarked: false }], nextOffset: null }); });
    expect(screen.getByRole('textbox')).toHaveValue('Correct note');
    expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled();
  });

  it('does not close a new annotation editor when a previous target save finishes', async () => {
    let finishSave!: (value: unknown) => void;
    let finishLoad!: (value: unknown) => void;
    send.mockResolvedValueOnce({ annotations: [{ ...target, note: 'Old note', bookmarked: true }], nextOffset: null })
      .mockReturnValueOnce(new Promise(resolve => { finishSave = resolve; }))
      .mockReturnValueOnce(new Promise(resolve => { finishLoad = resolve; }));
    const close = vi.fn();
    const other = { ...target, messageUuid: 'assistant-new' };
    const { rerender } = render(<ConversationAnnotationEditor target={target} onClose={close} />);
    await waitFor(() => expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled());
    fireEvent.click(screen.getByRole('button', { name: 'Save' }));
    rerender(<ConversationAnnotationEditor target={other} onClose={close} />);
    expect(screen.getByRole('textbox')).toHaveValue('');
    await act(async () => { finishSave({ annotation: { ...target, note: 'Old note', bookmarked: true } }); });
    expect(close).not.toHaveBeenCalled();
    expect(screen.getByRole('textbox')).toBeDisabled();
    await act(async () => { finishLoad({ annotations: [], nextOffset: null }); });
    expect(screen.getByRole('button', { name: 'Save' })).toBeEnabled();
  });
});
